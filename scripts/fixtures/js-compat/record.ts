/**
 * Records what JavaScript answers, for the Rust crate rust/crates/js-compat to be tested against.
 *
 *   scripts/fixtures/js-compat/record.sh               write the committed sample
 *   scripts/fixtures/js-compat/record.sh --check       fail if the committed sample differs from what the runtime says now
 *   scripts/fixtures/js-compat/record.sh --full        100,000 generated inputs per function, not committed
 *
 * ⛔ ONLY THE LIVE IMAGE'S BUN MAY RECORD. A Mac's Bun links Apple's ICU (measured 2026-12-25, Bun 1.5.0: ICU 78.1 / Unicode 17
 * there, 79.1 / 18 in the image), and the two disagree on dates: "5 Sept" against "5 Sep". record.sh runs this inside the image.
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { FUNCTIONS } from './functions'
import { rng, seedOf } from './generate'

const ICU = '79.1'
const COMMITTED = 60

const args = process.argv.slice(2)
const out = args.find((a) => !a.startsWith('--'))
const full = args.includes('--full')
const check = args.includes('--check')
if (!out) throw new Error('usage: record.ts <output folder> [--full | --check]')
if (process.platform !== 'linux' || process.versions.icu !== ICU) {
  throw new Error(`record with the live image (Linux, ICU ${ICU}); this is ${process.platform}, ICU ${process.versions.icu}`)
}
if (new Date(2026, 0, 1).getTimezoneOffset() !== 0) throw new Error('record in UTC, as the server runs')

/** Values JSON cannot write: the non-finite numbers and negative zero, as tagged text. */
function plain(v: unknown): unknown {
  if (typeof v === 'number' && (!Number.isFinite(v) || Object.is(v, -0))) return { num: Object.is(v, -0) ? '-0' : String(v) }
  if (typeof v === 'string') return v.toWellFormed()
  return Array.isArray(v) ? v.map(plain) : v
}

mkdirSync(out, { recursive: true })
const stale: string[] = []
for (const [name, f] of Object.entries(FUNCTIONS)) {
  const r = rng(seedOf(name))
  const inputs = [...f.edges, ...Array.from({ length: full ? 100_000 : COMMITTED }, () => f.make(r)), ...(full ? (f.more?.() ?? []) : [])]
  const lines = inputs.map((input) => {
    let answer: unknown
    try { answer = plain(f.run(...input)) } catch (e) {
      if (!f.throws || !(e instanceof f.throws)) throw e
      answer = { throws: true }
    }
    return JSON.stringify([plain(input), answer])
  })
  const head = JSON.stringify({ fn: name, js: f.js, bun: process.versions.bun, icu: process.versions.icu, unicode: process.versions.unicode })
  const body = `${head}\n${lines.join('\n')}\n`
  const path = join(out, `${name}.jsonl`)
  if (!check) writeFileSync(path, body)
  else {
    let had = ''
    try { had = readFileSync(path, 'utf8') } catch { /* reported as stale */ }
    if (had !== body) stale.push(name)
  }
}
if (stale.length) {
  console.error(`the committed sample differs from this runtime for: ${stale.join(', ')}`)
  process.exit(1)
}
console.log(`${check ? 'checked' : 'recorded'} ${Object.keys(FUNCTIONS).length} functions`)
