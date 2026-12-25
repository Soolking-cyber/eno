// A fingerprint of the TypeScript behind each ported route. The recorded cases ask fixed questions, so they do not notice a new query
// parameter, or two limits that changed places; this notices every change of the code, and says which Rust file to look at.
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import ts from 'typescript'
import { ROOT } from './env'
import { parse, resolveModule } from './source'

const GEO = 'rust/crates/eno-geo/src'
/** Every address of rust/routes.toml: its route under src/app, and the Rust file that answers instead. */
const PORTED: Record<string, { route: string; rust: string }> = {
  '/.well-known/openai-apps-challenge': { route: 'api/well-known/openai-apps-challenge', rust: 'rust/crates/eno-server/src/documents.rs' },
  '/api/geo': { route: 'api/geo', rust: `${GEO}/units.rs` },
  '/api/geo/boundaries': { route: 'api/geo/boundaries', rust: `${GEO}/boundaries.rs` },
  '/api/geo/ward-areas': { route: 'api/geo/ward-areas', rust: `${GEO}/ward_areas.rs` },
  '/api/geo/boundary': { route: 'api/geo/boundary', rust: `${GEO}/boundary.rs` },
  '/api/fx': { route: 'api/fx', rust: `${GEO}/fx.rs` },
  '/api/geocode/suggest': { route: 'api/geocode/suggest', rust: `${GEO}/suggest.rs` },
  '/api/geocode/search': { route: 'api/geocode/search', rust: `${GEO}/search.rs` },
  '/api/reverse-geocode': { route: 'api/reverse-geocode', rust: `${GEO}/reverse.rs` },
}
/** Rust's own, not Next's. */
const NEW = new Set(['/api/rs/healthz'])

/** Data that geo.json has already, the Prisma client, and the pool: their changes are seen elsewhere or have no counterpart. */
const LEFT_OUT = [/^src\/generated\//, /^src\/data\//, /^src\/components\/marketplace\/listings-explorer\.constants\.ts$/, /^src\/lib\/db\.ts$/]
/** Counted, but what they import is not: sign-in, roles and logs, which no ported route uses. */
const NOT_FOLLOWED = new Set(['src/lib/api/handler.ts', 'src/lib/ratelimit.ts'])

export type Sources = Record<string, { rust: string; files: Record<string, string> }>

/** The code without its comments and layout. */
const print = ts.createPrinter({ removeComments: true })
export const fingerprint = (file: ts.SourceFile): string => createHash('sha256').update(print.printFile(file)).digest('hex').slice(0, 16)

/** Files this one runs code of; `import type` brings none. */
function imported(file: ts.SourceFile): string[] {
  return file.statements.flatMap((s) => {
    if (!(ts.isImportDeclaration(s) || ts.isExportDeclaration(s)) || !s.moduleSpecifier || !ts.isStringLiteral(s.moduleSpecifier)) return []
    if (ts.isImportDeclaration(s) ? s.importClause?.isTypeOnly : s.isTypeOnly) return []
    return resolveModule(file.fileName, s.moduleSpecifier.text) ?? []
  })
}

function filesOf(route: string): Record<string, string> {
  const found = new Map<string, string>()
  const open = [join(ROOT, 'src/app', route, 'route.ts')]
  for (let file = open.pop(); file; file = open.pop()) {
    const name = relative(ROOT, file)
    if (found.has(name) || LEFT_OUT.some((r) => r.test(name))) continue
    const source = parse(file)
    found.set(name, fingerprint(source))
    if (!NOT_FOLLOWED.has(name)) open.push(...imported(source))
  }
  return Object.fromEntries([...found].sort(([a], [b]) => (a < b ? -1 : 1)))
}

/** Every address in rust/routes.toml. */
export function rustPaths(toml = readFileSync(join(ROOT, 'rust/routes.toml'), 'utf8')): string[] {
  const lines = [...toml.matchAll(/^paths = (\[.*\])$/gm)]
  if (lines.length !== toml.match(/^\[\[group\]\]/gm)?.length) throw new Error('rust/routes.toml: a group without its paths on one line')
  return lines.flatMap((m) => JSON.parse(m[1]) as string[])
}

export function sources(): Sources {
  const paths = rustPaths()
  const missing = paths.filter((p) => !PORTED[p] && !NEW.has(p))
  if (missing.length) throw new Error(`scripts/contract/lib/sources.ts: PORTED does not say which files answer ${missing.join(', ')}`)
  return Object.fromEntries(paths.filter((p) => PORTED[p]).map((p) => [p, { rust: PORTED[p].rust, files: filesOf(PORTED[p].route) }]))
}

/** One line for each file that differs, with every Rust file that has to follow it. */
export function sourceDrift(had: Sources, now: Sources): string[] {
  const out = new Map<string, Set<string>>()
  for (const path of new Set([...Object.keys(had), ...Object.keys(now)])) {
    const [a, b] = [had[path]?.files ?? {}, now[path]?.files ?? {}]
    for (const file of new Set([...Object.keys(a), ...Object.keys(b)])) {
      if (a[file] === b[file]) continue
      const what = `${file} ${!a[file] ? 'is new here' : !b[file] ? 'is no longer used' : 'changed'}`
      out.set(what, (out.get(what) ?? new Set()).add((now[path] ?? had[path]).rust))
    }
  }
  return [...out].map(([what, rust]) => `${what}: ${[...rust].join(', ')} must do the same`)
}
