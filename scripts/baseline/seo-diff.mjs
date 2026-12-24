#!/usr/bin/env bun
// Compares two captures page by page. Exit 0 = the same after the allow-list, 1 = differences, 2 = nothing was compared.
//   bun scripts/baseline/seo-diff.mjs a b [--only id] [--strict] [--full]
// --strict drops the allow-list: for two servers on the same database at the same moment. --full prints every difference.
import { createHash } from 'node:crypto'
import { existsSync, readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { args } from './args.mjs'
import { buildOf, extract } from './extract.mjs'
import { PRIVATE_DIR } from './net.mjs'
import { variants } from './pages.mjs'

export const hashOf = (s) => createHash('sha256').update(s).digest('hex').slice(0, 32)

const ALLOW = new URL('../../e2e/baseline/allow.json', import.meta.url)
const allow = () => JSON.parse(readFileSync(ALLOW, 'utf8'))
export const loadMasks = () => allow().masks
export const loadRules = () => allow().text.map((r) => ({ ...r, re: new RegExp(r.pattern, r.flags ?? 'gu'), hits: 0 }))

/** Each string is rewritten on both sides, so a rule can hide a number and never a missing sentence. */
export function applyRules(facts, rules, page) {
  const mine = rules.filter((r) => !r.pages || r.pages.some((p) => p === page.id || p === page.key))
  const visit = (v, field) => {
    if (typeof v === 'string') {
      for (const r of mine) {
        if (!r.fields.includes(field)) continue
        const next = v.replace(r.re, r.to)
        if (next !== v) { r.hits++; v = next }
      }
      return v
    }
    if (Array.isArray(v)) return v.map((x) => visit(x, field))
    if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, visit(x, field)]))
    return v
  }
  return Object.fromEntries(Object.entries(facts).map(([field, v]) => [field, visit(v, field)]))
}

const show = (v) => (v === undefined ? '(missing)' : JSON.stringify(v))

function deep(a, b, path, out) {
  if (Object.is(a, b)) return
  const obj = (x) => x && typeof x === 'object'
  if (obj(a) && obj(b) && Array.isArray(a) === Array.isArray(b)) {
    if (Array.isArray(a) && a.every((x) => typeof x === 'string') && b.every((x) => typeof x === 'string')) return lines(a, b, path, out)
    for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) deep(a[k], b[k], `${path}.${k}`, out)
    return
  }
  out.push(`${path}: ${show(a)} → ${show(b)}`)
}

/** Lists of strings, order included: what went, what came, by longest common subsequence. */
function lines(a, b, path, out) {
  let s = 0
  while (s < a.length && s < b.length && a[s] === b[s]) s++
  let ea = a.length, eb = b.length
  while (ea > s && eb > s && a[ea - 1] === b[eb - 1]) { ea--; eb-- }
  const x = a.slice(s, ea), y = b.slice(s, eb), n = x.length, m = y.length
  if (!n && !m) return
  const w = m + 1, len = new Uint32Array((n + 1) * w)
  for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) len[i * w + j] = x[i] === y[j] ? len[(i + 1) * w + j + 1] + 1 : Math.max(len[(i + 1) * w + j], len[i * w + j + 1])
  for (let i = 0, j = 0; i < n || j < m;) {
    if (i < n && j < m && x[i] === y[j]) { i++; j++ }
    else if (i < n && (j >= m || len[(i + 1) * w + j] >= len[i * w + j + 1])) out.push(`${path}: - ${x[i++]}`)
    else out.push(`${path}: + ${y[j++]}`)
  }
}

export function diffFacts(a, b) {
  const out = []
  for (const field of Object.keys(a)) {
    if (field !== 'jsonld') { deep(a[field], b[field], field, out); continue }
    const byName = (list) => { const seen = {}; return Object.fromEntries(list.map(([t, v]) => [`${t}#${(seen[t] = (seen[t] ?? 0) + 1)}`, v])) }
    deep(byName(a.jsonld), byName(b.jsonld), 'jsonld', out)
  }
  return out
}

export function readCapture(dir, key) {
  const file = join(dir, `${key}.json`)
  if (!existsSync(file)) return null
  const meta = JSON.parse(readFileSync(file, 'utf8'))
  const html = readFileSync(join(dir, `${key}.html`), 'utf8')
  // A capture from a test server: its own address is put back, so redirects compare.
  const home = (url) => url.replace(meta.base, 'https://eno.vn')
  meta.hops = meta.hops.map((h) => ({ ...h, url: home(h.url), location: home(h.location) }))
  if (meta.headers.location) meta.headers.location = home(meta.headers.location)
  return { meta, html }
}

/** What the page is on the list for. Without this a listing that has gone compares equal to itself and proves nothing. */
export function unmet(facts, expect) {
  const out = []
  const status = expect.status ?? 200
  if (facts.status !== status) out.push(`status ${facts.status}, expected ${status}`)
  if (expect.jsonld && !facts.jsonld.some(([type]) => type === expect.jsonld)) out.push(`no ${expect.jsonld} JSON-LD`)
  if (expect.noJsonld && facts.jsonld.some(([type]) => type === expect.noJsonld)) out.push(`has ${expect.noJsonld} JSON-LD`)
  if (expect.digest && !facts.reach.guideDigest) out.push('no guide digest tag')
  return out
}

export const captureDir = (name) => (existsSync(resolve(name)) ? resolve(name) : join(PRIVATE_DIR, 'captures', name))

function main() {
  const o = args({ only: '', strict: false, full: false })
  const [A, B] = o._.map(captureDir)
  if (!A || !B) throw new Error('usage: seo-diff.mjs <capture> <capture> [--only id] [--strict] [--full]')
  const rules = o.strict ? [] : loadRules()
  let compared = 0, changed = 0
  const missing = [], seen = [{}, {}] // build → when its pages were read
  for (const v of variants({ only: o.only ? o.only.split(',') : null })) {
    const a = readCapture(A, v.key), b = readCapture(B, v.key)
    if (!a || !b) { missing.push(v.key); continue }
    compared++
    for (const [i, c] of [a, b].entries()) (seen[i][buildOf(c.html) ?? 'no build id'] ??= []).push(c.meta.at)
    const [fa, fb] = [a, b].map((c) => applyRules(extract(c.html, c.meta), rules, v))
    const d = [...[fa, fb].flatMap((f, i) => unmet(f, v.expect).map((m) => `${o._[i]} no longer shows what it is listed for: ${m}`)), ...diffFacts(fa, fb)]
    if (!d.length) continue
    changed++
    console.log(`\n✗ ${v.key}  ${v.path}  ${d.length} difference(s)`)
    for (const line of o.full ? d : d.slice(0, 12)) console.log(`   ${line.length > 400 && !o.full ? `${line.slice(0, 400)}…` : line}`)
    if (!o.full && d.length > 12) console.log(`   … ${d.length - 12} more (--full)`)
  }
  console.log(`\n${compared} pages compared, ${changed} differ, ${missing.length} missing${missing.length ? `: ${missing.join(', ')}` : ''}`)
  // A difference between two releases can be the release's own work; between pages of one release it cannot.
  for (const [i, builds] of seen.entries()) for (const [id, at] of Object.entries(builds)) console.log(`   ${o._[i]}: ${at.length} pages of build ${id}, read ${at.sort()[0]} to ${at.at(-1)}`)
  for (const r of rules) console.log(`   allowed ${String(r.hits).padStart(5)} × ${r.name}: ${r.why}`)
  if (!compared) process.exit(2)
  if (changed || missing.length) process.exit(1)
}
if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) main()
