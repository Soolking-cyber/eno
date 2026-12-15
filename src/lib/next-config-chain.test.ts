/**
 * next.config.ts is compiled by Next's own loader BEFORE the tsconfig `@/` aliases exist, so any module it reaches through relative
 * imports must not import through `@/`: the build stops at "Cannot find module './src/lib/edition'" (eno.vn deploy of 2026-12-15,
 * phone-guides.ts → lang-pinned.ts). tsc, eslint and every other test pass on such an import; this walk is the check.
 * Type-only imports are erased by the transpile and are allowed.
 */
import { existsSync, readFileSync, statSync } from 'node:fs'
import { dirname, join, relative, resolve } from 'node:path'
import { describe, expect, it } from 'vitest'

const ROOT = resolve(__dirname, '../..')
// One statement per match: the clause before `from` is a brace list, `* as x`, a default name (optionally `, { … }`) or `*`, so a
// match cannot run on from an `export type T = { … }` into the next statement. Plus bare `import '…'`, `require('…')`, `import('…')`.
const STATIC_RE = /^\s*(?:import|export)\s+(type\s+)?(?:\{[^}]*\}|\*\s+as\s+\w+|\*|\w+(?:\s*,\s*(?:\{[^}]*\}|\*\s+as\s+\w+))?)\s+from\s+['"]([^'"]+)['"]/gm
const OTHER_RE = /(?:^\s*import\s+|\brequire\s*\(\s*|\bimport\s*\(\s*)['"]([^'"]+)['"]/gm

function specifiers(src: string): string[] {
  const out: string[] = []
  for (const [, typeOnly, spec] of src.matchAll(STATIC_RE)) if (!typeOnly) out.push(spec)
  for (const [, spec] of src.matchAll(OTHER_RE)) out.push(spec)
  return out
}

function resolveFile(from: string, spec: string): string | null {
  const base = resolve(dirname(from), spec)
  const ts = base.replace(/\.(c|m)?js$/, '.ts')
  for (const c of [base, ts, `${base}.ts`, `${base}.tsx`, `${base}.js`, `${base}.mjs`, join(base, 'index.ts')]) {
    if (existsSync(c) && statSync(c).isFile()) return c
  }
  return null
}

function walk(): { seen: string[]; aliased: string[]; unresolved: string[] } {
  const seen = new Set<string>()
  const aliased: string[] = []
  const unresolved: string[] = []
  const queue = [join(ROOT, 'next.config.ts')]
  while (queue.length) {
    const file = queue.pop()!
    if (seen.has(file)) continue
    seen.add(file)
    for (const spec of specifiers(readFileSync(file, 'utf8'))) {
      if (spec.startsWith('@/')) aliased.push(`${relative(ROOT, file)} → ${spec}`)
      else if (spec.startsWith('.')) {
        const next = resolveFile(file, spec)
        if (next) queue.push(next)
        else unresolved.push(`${relative(ROOT, file)} → ${spec}`)
      }
    }
  }
  return { seen: [...seen].map((f) => relative(ROOT, f)), aliased, unresolved }
}

describe('modules next.config.ts loads', () => {
  it('never import through the @/ alias', () => {
    const { seen, aliased, unresolved } = walk()
    expect(seen).toContain('src/lib/phone-guides.ts')
    // A relative import the walk cannot follow would hide everything behind it.
    expect(unresolved).toEqual([])
    expect(aliased).toEqual([])
  })
})
