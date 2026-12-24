// What a new guide, a new page or a changed limit moves, kept apart from the rules: `export.ts --check` fails on a rule only.
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import type { Known, LimitSite } from './source'
import { ROOT } from './env'

/** `(?:about|account|…)`: more than ten plain page names. A pattern's own short alternatives, and anything with a `/` or `*`, stay. */
const PAGE_LIST = /\(\?:((?:[~a-z0-9.\\-]+\|){10,}[~a-z0-9.\\-]+)\)/g
export const hasPageList = (source: string): boolean => source.search(PAGE_LIST) >= 0

/** Every page list inside `value` replaced by its number; the names go to `lists`. Never merged: two lists that are equal today may part. */
export function takePageLists<T>(value: T, lists: string[][]): T {
  return JSON.parse(JSON.stringify(value), (_key, v: unknown) =>
    typeof v === 'string' ? v.replace(PAGE_LIST, (_all, names: string) => `(?:<page list ${lists.push(names.split('|')) - 1}>)`) : v) as T
}

type Sites = { note: string; sites: LimitSite[] }
const name = (k: Known) => (typeof k === 'object' ? k.expr : String(k))

/** Every string literal in the Rust sources: a limit counts as shared with Rust once its bucket is written there. */
export function namedInRust(dir = join(ROOT, 'rust/crates')): Set<string> {
  const out = new Set<string>()
  for (const e of readdirSync(dir, { withFileTypes: true, recursive: true })) {
    if (!e.isFile() || !e.name.endsWith('.rs')) continue
    for (const m of readFileSync(join(e.parentPath, e.name), 'utf8').matchAll(/"([^"\\\n]+)"/g)) out.add(m[1])
  }
  return out
}

/** The limits that differ, by bucket: `used` ones Rust names, or whose bucket is only known at run time, and the rest. */
export function limitDrift(had: Sites, now: Sites, rust: Set<string>): { used: string[]; unused: string[] } {
  const used: string[] = [], unused: string[] = []
  if (had.note !== now.note) used.push('the note changed')
  const group = (s: Sites) => {
    const m = new Map<string, { lines: string[]; computed: boolean }>()
    for (const site of s.sites) {
      const at = m.get(name(site.bucket)) ?? { lines: [], computed: false }
      at.lines.push(JSON.stringify(site))
      at.computed ||= typeof site.bucket === 'object'
      m.set(name(site.bucket), at)
    }
    return m
  }
  const [a, b] = [group(had), group(now)]
  for (const bucket of new Set([...a.keys(), ...b.keys()])) {
    const [x, y] = [a.get(bucket), b.get(bucket)]
    if (JSON.stringify(x?.lines) === JSON.stringify(y?.lines)) continue
    const line = `limit ${bucket} ${!x ? 'is new' : !y ? 'is gone' : 'changed'}`
    ;(rust.has(bucket) || x?.computed || y?.computed ? used : unused).push(line)
  }
  return { used, unused }
}
