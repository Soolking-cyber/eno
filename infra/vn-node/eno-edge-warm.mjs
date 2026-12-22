#!/usr/bin/env bun
// eno · keep a Cloudflare copy of the most-read pages ready (owner "yes", 2026-12-22). Run by eno-edge-warm.timer every 8 minutes.
//
// WHY. A visitor whose data centre has no copy waits for this box: 0.3–0.5 s in Asia, 1.5 s far away. A copy lives 6 h and every deploy
// empties them all, so on a replay of real visits a copy was ready for 38 % of them; with the 50 most-read pages kept ready, 57 %.
// HOW. The box's own requests land on HKG and fill its copy; the Worker sees this user agent and refills the shared tier that every other
// data centre asks (infra/cloudflare/eno-html-edge-cache.js, warmTier). The tier keeps a copy 15 min and only a run that finds it empty
// refills it, so every 8 min leaves it empty about 1 minute in 16: accepted, a shorter interval costs more of the free requests below.
// ⚠️ COST: 50 pages × 180 runs = 9,000 of the Worker's 100,000 free requests a day. Read the usage before raising PAGES.
// The list: the pages real browsers reported from in the last 14 days (the page-speed beacon's Referer in nginx's log), rebuilt once a day.
// A page no copy can be kept of (DYN in both languages, a redirect, a 404) leaves the list until the next rebuild; a few spares take its place.
// ⚠️ A page that serves both languages at one address is kept ready in English only (Vietnamese readers' own pages are /vi and /huong-dan).
// Only paths are kept. Advisory: it always exits 0, and it sends nothing while a deploy is swapping.
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, readdirSync, renameSync, statSync, utimesSync, writeFileSync } from 'node:fs'

export const PAGES = 50
const SPARES = 15
const DAY = 86_400_000
const LOGS = '/var/log/nginx'
const LIST = '/var/lib/eno/edge-warm.json'
const STOP = '/opt/eno/deploy-incomplete'
const LINE = /^(\S+) \S+ \S+ \[[^\]]+\] "POST \/api\/page-speed [^"]*" \d+ \d+ "https:\/\/eno\.vn(\/[^"?#]*)[^"]*" "([^"]*)"/

const SECTIONS = new Set(['c', 'vi', 'guide', 'guides', 'huong-dan', 'legal', 'regulations', 'trust', 'about', 'contact', 'partners', 'returns', 'schools', 'brands', 'gia', 'price', 'teach-in-vietnam', 'tools', 'privacy', 'terms', 'safety'])
const FOLDER = /^(ru|ko|fr|zh-hans|zh-hant|ja|km|ms|th|hi|fil|id|lo|de|pl|ta|es|my|tr|ar)$/

/** Pages the Worker may keep. Force-dynamic ones slip through; the first answer drops them (warm's `dead`). Pure. */
export function warmable(path) {
  if (path === '/') return true
  if (!/^\/[a-z0-9/-]{1,150}$/.test(path)) return false
  const seg = path.split('/')
  return SECTIONS.has(seg[1]) || FOLDER.test(seg[1]) || (seg.length === 2 && seg[1].includes('-') && seg[1] !== 'vietnam-evisa')
}

/** The most-read pages, one visit per reader and page. Pure. */
export function topPages(lines, n = PAGES) {
  const seen = new Set()
  const count = new Map()
  for (const l of lines) {
    const m = LINE.exec(l)
    if (!m || !warmable(m[2])) continue
    const who = `${m[1]} ${m[3]} ${m[2]}`
    if (seen.has(who)) continue
    seen.add(who)
    count.set(m[2], (count.get(m[2]) ?? 0) + 1)
  }
  return [...count].sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1)).slice(0, n).map(([path]) => path)
}

/** What answered: the Worker's own label in Server-Timing (`ecache`), or null. Pure. */
export function answeredBy(headers) {
  return /ecache;desc="([A-Z]+)"/.exec(headers.get('server-timing') ?? '')?.[1] ?? null
}

/** Ask for each page as an English reader; a page only a Vietnamese reader can share (DYN in English) is asked again as one. */
export async function warm(paths, { ask, stopped = () => false, workers = 4 }) {
  const totals = {}
  const dead = []
  const queue = [...paths]
  const add = (k) => { totals[k] = (totals[k] ?? 0) + 1 }
  await Promise.all(Array.from({ length: workers }, async () => {
    for (let path = queue.shift(); path !== undefined && !stopped(); path = queue.shift()) {
      const state = await ask(path, 'en').catch(() => 'FAILED')
      const last = state === 'DYN' ? await ask(path, 'vi').catch(() => 'FAILED') : state
      add(last)
      if (/^(DYN|HTTP3\d\d|HTTP404|HTTP410)$/.test(last)) dead.push(path) // never a 403, a 429 or no label (the Worker skipped past its daily limit): those pass
    }
  }))
  return { totals, dead }
}

async function ask(path, lang) {
  const r = await fetch(`https://eno.vn${path}`, { headers: { 'user-agent': 'eno-edge-warm/1 (+https://eno.vn/about)', 'accept-language': lang }, redirect: 'manual', signal: AbortSignal.timeout(15_000) })
  await r.arrayBuffer() // the copy is stored as its body is read
  return r.status === 200 ? answeredBy(r.headers) ?? 'NONE' : `HTTP${r.status}`
}

/** The list on disk, or null when there is none or it is damaged (then it is rebuilt). */
function saved() {
  try {
    const l = JSON.parse(readFileSync(LIST, 'utf8'))
    return Array.isArray(l) && l.length ? l : null
  } catch { return null }
}
function save(pages) {
  writeFileSync(`${LIST}.new`, JSON.stringify(pages))
  renameSync(`${LIST}.new`, LIST)
}

/** Today's list; yesterday's when the log cannot be read. */
function list(now) {
  const old = saved()
  if (old && now - statSync(LIST).mtimeMs < DAY) return old
  try {
    const files = readdirSync(LOGS).filter((f) => /^eno-vn\.access\.log/.test(f)).map((f) => `${LOGS}/${f}`).filter((f) => now - statSync(f).mtimeMs < 14 * DAY)
    const out = execFileSync('zgrep', ['-h', 'POST /api/page-speed', ...files], { encoding: 'utf8', maxBuffer: 512 * 1024 * 1024 })
    const pages = topPages(out.split('\n'), PAGES + SPARES)
    if (pages.length < 10) throw new Error(`only ${pages.length} pages found in the log`)
    mkdirSync('/var/lib/eno', { recursive: true })
    save(pages)
    return pages
  } catch (e) {
    if (!old) throw e
    console.log(`eno-edge-warm: kept the old list (${String(e?.message ?? e).slice(0, 160)})`)
    return old
  }
}

if (import.meta.main) {
  try {
    const t0 = Date.now()
    if (existsSync(STOP)) console.log('eno-edge-warm: a deploy is swapping; nothing sent')
    else {
      const pages = list(t0)
      const built = statSync(LIST).mtime
      const { totals, dead } = await warm(pages.slice(0, PAGES), { ask, stopped: () => existsSync(STOP) })
      if (dead.length && dead.length < pages.length / 2) {
        save(pages.filter((p) => !dead.includes(p)))
        utimesSync(LIST, built, built) // still rebuilt a day after it was read from the log
      }
      console.log(`eno-edge-warm: ${JSON.stringify(totals)}${dead.length ? `, dropped ${dead.join(' ')}` : ''} in ${Date.now() - t0} ms`)
    }
  } catch (e) {
    console.log(`eno-edge-warm: skipped (${String(e?.message ?? e).slice(0, 200)})`)
  }
}
