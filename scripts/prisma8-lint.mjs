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
import ts from 'typescript'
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

// Value imports only: `import type … from` / `export type … from` bundle nothing and call nothing.
// ⛔ Only a real import/export CLAUSE (`{ … }`, `* as X`, `X`) before `from` — never "any text up to the next from", which
// swallowed a following value import in semicolon-free code (gate 2026-12-20; self-test below).
const TYPE_ONLY = /\b(?:import|export)\s+type(?:\s*\{[^}]*\}|\s*\*(?:\s+as\s+\w+)?|\s+\w+)\s*from\s*['"][^'"]+['"]/g
{
  const sample = "export type Row = { id: string }\nexport { loadRows } from '@/lib/rows8'\nimport type { A } from './a'\nimport type * as B from './b'\nimport type C from './c'\nimport types from './types'\nimport typography from './typo'\n"
  const kept = [...sample.replace(TYPE_ONLY, '').matchAll(SPEC)].map((m) => m[1])
  if (kept.join() !== '@/lib/rows8,./types,./typo') { console.error(`prisma8-lint: TYPE_ONLY self-test failed: kept ${JSON.stringify(kept)}`); process.exit(2) }
}
const imports = new Map()
const bare = new Map() // package imports (not resolved to a file), for the client-bundle check
for (const [f, s] of src) {
  const out = new Set()
  const pkgs = new Set()
  for (const m of s.replace(TYPE_ONLY, '').matchAll(SPEC)) {
    const r = resolve(f, m[1])
    if (r) out.add(r)
    else pkgs.add(m[1])
  }
  imports.set(f, out)
  bare.set(f, pkgs)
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
// ── Nothing of Prisma 8 in the BROWSER bundle ─────────────────────────────────────────────────────────────────────────
// The ORM runtime, the 1 MB contract, the clients and the filter compiler are server code. A module that imports any of
// them must not be reachable from a 'use client' module. Reachability stops at a 'use server' module (a client gets a
// reference to a server action, not its code) and ignores type-only imports (gate 2026-12-20).
const P8_SERVER = (f) => P8_TARGETS.has(f) || f.startsWith('src/lib/where8/') || f === 'src/prisma/contract.json' ||
  [...(bare.get(f) ?? [])].some((p) => p.startsWith('@prisma/orm-')) || [...(imports.get(f) ?? [])].some((i) => i === 'src/prisma/contract.json')
// The file's LEADING directive only (after comments and blank lines) — a 'use server' inside a function body or a
// comment does not make a module a server-action module (gate 2026-12-20).
// A block comment cannot run past its own `*/` (no backtracking over code), and other directives may come first
// ('use strict'). Self-test below.
const LEADING = `^(?:\\s|//[^\\n]*\\n|/\\*(?:[^*]|\\*(?!/))*\\*/|['"]use [a-z ]+['"];?)*`
const USE = (f, what) => new RegExp(`${LEADING}['"]use ${what}['"]`).test(src.get(f) ?? '')
{
  const t = (code, what) => new RegExp(`${LEADING}['"]use ${what}['"]`).test(code)
  const cases = [
    [`/* header */\nimport { db8 } from 'x'\nasync function save() {\n  /* note */\n  'use server'\n}\n`, 'server', false],
    [`// a\n/* b */\n'use server'\nexport async function f() {}\n`, 'server', true],
    [`'use strict'\n'use client'\n`, 'client', true],
    [`'use no memo'\n'use client'\n`, 'client', true],
    [`${'/* c */'.repeat(40)}\nexport const x = 1\n`, 'client', false],
  ]
  for (const [code, what, want] of cases) if (t(code, what) !== want) { console.error(`prisma8-lint: directive self-test failed: ${JSON.stringify(code.slice(0, 60))}`); process.exit(2) }
}
const prev = new Map()
const queue = [...src.keys()].filter((f) => USE(f, 'client'))
const seen = new Set(queue)
while (queue.length) {
  const f = queue.shift()
  // A 'use server' module reached from the client is a server action: the client holds a reference, not its code.
  if (!USE(f, 'client') && USE(f, 'server')) continue
  if (P8_SERVER(f)) {
    const path = []
    for (let c = f; c; c = prev.get(c)) path.unshift(c)
    bad.push(`${f}: Prisma 8 server code reached from a 'use client' module: ${path.join(' → ')}`)
    continue
  }
  for (const i of imports.get(f) ?? []) if (!seen.has(i)) { seen.add(i); prev.set(i, f); queue.push(i) }
}

// ── No object-form filter on Prisma 8 (gate 2026-12-20) ──────────────────────────────────────────────────────────────────
// `.where({ id })` DROPS a key whose value is undefined: `.where({ profileId: undefined }).first()` returns the FIRST ROW of
// the table (measured). Prisma 7's findUnique threw there, so a port of it would read someone else's row on a bad input.
// The callback form `.where((t) => t.id.eq(id))` matches nothing for undefined — it fails closed. So Prisma 8 code writes
// filters as callbacks (or through where8From7, which mirrors Prisma 7's findMany, where undefined means "no condition").
// db8-client.ts also refuses it at run time; this catches it when written.
//
// ⚠️ READ WITH THE TYPESCRIPT PARSER, NOT A REGEX (gate 2026-12-20): stripping comments and strings by pattern blanked real
// code after a `/*` inside a string or a line comment ('image/*', `// purge /listings/*`) — a lint that fails OPEN. The
// syntax tree is exact: a `.where(…)` call whose first argument is an object literal, or a ternary / `??` / `||` / `&&` with one
// in a branch (parentheses, `as` and `satisfies` unwrapped), in any TypeScript source that touches `.orm.public`.
const OBJECT_WHERE_ARG = (node) => {
  while (ts.isParenthesizedExpression(node) || ts.isAsExpression(node) || ts.isSatisfiesExpression(node) || ts.isNonNullExpression(node)) node = node.expression
  if (ts.isObjectLiteralExpression(node)) return true
  if (ts.isConditionalExpression(node)) return OBJECT_WHERE_ARG(node.whenTrue) || OBJECT_WHERE_ARG(node.whenFalse)
  if (ts.isBinaryExpression(node) && [ts.SyntaxKind.QuestionQuestionToken, ts.SyntaxKind.BarBarToken, ts.SyntaxKind.AmpersandAmpersandToken].includes(node.operatorToken.kind)) return OBJECT_WHERE_ARG(node.left) || OBJECT_WHERE_ARG(node.right)
  if (ts.isTypeAssertionExpression(node)) return OBJECT_WHERE_ARG(node.expression)
  return false
}
const objectWheres = (file, code) => {
  const sf = ts.createSourceFile(file, code, ts.ScriptTarget.Latest, true, file.endsWith('.tsx') ? ts.ScriptKind.TSX : ts.ScriptKind.TS)
  const lines = []
  const visit = (n) => {
    if (ts.isCallExpression(n) && ts.isPropertyAccessExpression(n.expression) && n.expression.name.text === 'where' && n.arguments[0] && OBJECT_WHERE_ARG(n.arguments[0])) {
      lines.push(sf.getLineAndCharacterOfPosition(n.arguments[0].getStart(sf)).line + 1)
    }
    ts.forEachChild(n, visit)
  }
  visit(sf)
  return lines
}
{
  const t = (code) => objectWheres('probe.ts', code).length
  const cases = [
    ['db8.orm.public.X.where({ id }).first()', 1],
    ['X.where(\n  { id: a })', 1],
    ['X.where((x) => x.id.eq(a))', 0],
    ['db.x.findMany({ where: { id } })', 0],
    ["// purge /listings/*\nawait db8.orm.public.Listing.where({ sellerId }).all()\n/** next */", 1],
    ["const glob = 'image/*'\nX.where({ id })", 1],
    ['const s = `${await X.where({ id }).first()}`', 1],
    ['const r = /[`]/\nX.where({ id })', 1],
    ["const u = '//cdn.x'; X.where({ id })", 1],
    ['X.where(id ? { id } : { slug })', 1],
    ['X.where((cond ?? { id }) as never)', 1],
    ['X.where(/* note */ { id })', 1],
    ['X.where(id && { id })', 1],
    ['X.where(<never>{ id })', 1],
    ["const m = `.where({ ${k} })` // .where({ a })", 0],
    ['X.where(where8From7("Listing", { id }))', 0],
  ]
  for (const [code, want] of cases) if (t(code) !== want) { console.error(`prisma8-lint: object-where self-test failed on ${JSON.stringify(code)}: ${t(code)} ≠ ${want}`); process.exit(2) }
}
for (const [f, raw] of src) {
  if (!/\.tsx?$/.test(f) || /\.test\.tsx?$/.test(f) || f.startsWith('src/test/') || !/\.orm\s*\.\s*public\b/.test(raw)) continue
  for (const line of objectWheres(f, raw)) {
    bad.push(`${f}:${line}: object-form .where({…}) on Prisma 8 — an undefined value drops the condition; write a callback (.eq)`)
  }
}

if (bad.length) {
  console.error(`prisma8-lint: ${bad.length} problem(s) (docs/prisma8-move.md):\n  ${bad.join('\n  ')}`)
  process.exit(1)
}
console.log(`prisma8-lint: ok (${[...src.keys()].filter(isP8).length} module(s) on Prisma 8)`)
