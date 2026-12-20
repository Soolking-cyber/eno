#!/usr/bin/env node
/**
 * Prisma 7 → 8 move (docs/prisma8-move.md): code on Prisma 8 must never run INSIDE a Prisma 7 transaction. There it
 * runs on another connection — not atomic, blind to the transaction's uncommitted rows, and able to wait on a saturated
 * pool. So a helper moves in the same batch as every caller that hands it a transaction (gates 2026-12-20).
 *
 * "Prisma 8 code" = a module that imports `@/lib/db8` or `@/lib/pg-raw` (alias, relative path or dynamic `import()`).
 * "Prisma 7 transaction code" = a module that names `$transaction` (typed calls `$transaction<T>(` included) or a Prisma 7
 * `TransactionClient`.
 * Refused:
 *   1. one module that is both;
 *   2. a Prisma 7 transaction module that imports (statically, dynamically or by re-export) a Prisma 8 module — the
 *      likeliest form of the hazard: a helper ported with its `tx` argument dropped, still called inside the caller's
 *      transaction. Direct imports only, by design: following imports transitively would refuse every transaction
 *      module that reaches any ported code at all, which is everything once the move is under way.
 * Exit 1 lists the offenders.
 */
import { readFileSync, existsSync, statSync } from 'node:fs'
import { execFileSync } from 'node:child_process'
import { dirname, join, normalize } from 'node:path'

const files = execFileSync('git', ['ls-files', '-z', '--cached', '--others', '--exclude-standard', '--', 'src', 'scripts'], { encoding: 'utf8' })
  .split('\0').filter((f) => /\.(ts|tsx|mts|mjs|js)$/.test(f) && !/\.test\.(ts|tsx)$/.test(f) && !f.startsWith('src/generated/'))
const src = new Map()
for (const f of files) { try { src.set(f, readFileSync(f, 'utf8')) } catch {} }

const SPEC = /(?:\bfrom\s*|\bimport\s*\(\s*|\bimport\s+|\brequire\s*\(\s*)['"]([^'"]+)['"]/g
const P8_TARGETS = new Set(['src/lib/db8.ts', 'src/lib/db8-client.ts', 'src/lib/pg-raw.ts'])
const EXT = ['', '.ts', '.tsx', '.mts', '.mjs', '.js', '/index.ts', '/index.tsx']

function resolve(from, spec) {
  let base
  if (spec.startsWith('@/')) base = join('src', spec.slice(2))
  else if (spec.startsWith('.')) base = normalize(join(dirname(from), spec))
  else return null
  for (const e of EXT) {
    const p = base + e
    if (src.has(p) || (existsSync(p) && statSync(p).isFile())) return p
  }
  return null
}

const imports = new Map()
for (const [f, s] of src) {
  const out = new Set()
  for (const m of s.matchAll(SPEC)) { const r = resolve(f, m[1]); if (r) out.add(r) }
  imports.set(f, out)
}

const isP8 = (f) => !P8_TARGETS.has(f) && [...(imports.get(f) ?? [])].some((i) => P8_TARGETS.has(i))
// `\$transaction\b`, not `\$transaction(`: a typed call is `\$transaction<T>(…)` (gate 2026-12-20). A mention in a comment
// also counts — the safe side.
const isP7Tx = (f) => /\$transaction\b|\bTransactionClient\b/.test(src.get(f) ?? '')

const bad = []
for (const f of src.keys()) {
  if (!isP7Tx(f)) continue
  if (isP8(f)) bad.push(`${f}: uses Prisma 8 and a Prisma 7 transaction in one file`)
  for (const i of imports.get(f) ?? []) if (isP8(i)) bad.push(`${f}: has a Prisma 7 transaction and imports ${i}, which uses Prisma 8 — move them in one batch`)
}
if (bad.length) {
  console.error(`prisma8-lint: ${bad.length} problem(s) — Prisma 8 code must not run inside a Prisma 7 transaction (docs/prisma8-move.md):\n  ${bad.join('\n  ')}`)
  process.exit(1)
}
console.log(`prisma8-lint: ok (${[...src.keys()].filter(isP8).length} module(s) on Prisma 8)`)
