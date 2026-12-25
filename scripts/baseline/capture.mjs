#!/usr/bin/env bun
// Reads every page of e2e/baseline/pages.json once, as raw HTML without JavaScript, and keeps body, headers and redirects.
//   bun scripts/baseline/capture.mjs --base https://eno.vn --name a [--only home,guide.vi] [--again]
// A page already in the capture is kept, so an interrupted run goes on where it stopped. --again reads the pages anew.
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { args } from './args.mjs'
import { get, isLive, LIVE_CAP, liveLoads, PRIVATE_DIR } from './net.mjs'
import { variants } from './pages.mjs'

const a = args({ base: '', name: '', only: '', again: false })
if (!a.base || !a.name) throw new Error('usage: capture.mjs --base <origin> --name <capture> [--only id,id.lang] [--again]')
const base = a.base.replace(/\/$/, '')
const dir = join(PRIVATE_DIR, 'captures', a.name)
mkdirSync(dir, { recursive: true })

const other = readdirSync(dir).filter((f) => f.endsWith('.json')).map((f) => JSON.parse(readFileSync(join(dir, f), 'utf8')).base).find((b) => b !== base)
if (other) throw new Error(`capture "${a.name}" holds pages of ${other}; choose another name`)

const MAX_HOPS = 3
const run = new Date().toISOString()
const all = variants({ only: a.only ? a.only.split(',') : null })
const todo = all.filter((v) => a.again || !existsSync(join(dir, `${v.key}.json`)))
if (todo.length < all.length) console.log(`${all.length - todo.length} pages are in "${a.name}" already and were NOT read again (--again reads them)`)
let failed = 0
for (const v of todo) {
  const hops = [], cookies = []
  let url = base + v.path
  try {
    let r = await get(url, { lang: v.lang, base })
    cookies.push(...r.cookies)
    while (r.status >= 300 && r.status < 400 && r.headers.location && hops.length < MAX_HOPS) {
      hops.push({ url, status: r.status, location: r.headers.location })
      const next = new URL(r.headers.location, url)
      if (next.origin !== new URL(base).origin) break
      url = next.href
      // The status and target of a redirect are the finding. Its target is another page of the list or not our subject.
      if (!v.shots) break
      r = await get(url, { lang: v.lang, base })
      cookies.push(...r.cookies)
    }
    delete r.headers['set-cookie'] // names only: a cookie's value can identify a session
    writeFileSync(join(dir, `${v.key}.html`), r.body)
    writeFileSync(join(dir, `${v.key}.json`), JSON.stringify({ key: v.key, lang: v.lang, path: v.path, base, run, at: new Date().toISOString(), url, status: r.status, hops, cookies, headers: r.headers }, null, 1))
    console.log(`${v.key}  ${hops.map((h) => `${h.status} → `).join('')}${r.status}  ${r.body.length}`)
  } catch (e) {
    failed++
    console.error(`${v.key}  FAILED  ${e.message}`)
    if (/refused/.test(e.message)) break
  }
}
if (isLive(base)) console.log(`eno.vn page loads so far: ${liveLoads()} of ${LIVE_CAP}`)
if (failed) process.exit(1)
