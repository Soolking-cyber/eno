// A fingerprint of the TypeScript behind each ported route. The recorded cases ask fixed questions, so they do not notice a new query
// parameter, or two limits that changed places; this notices every change of the code, and says which Rust file to look at.
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import ts from 'typescript'
import { ROOT } from './env'
import { parse, resolveModule } from './source'

const GEO = 'rust/crates/eno-geo/src'
const PAGES = 'rust/crates/eno-pages/src/routes'
const AGENTS = 'rust/crates/eno-agents/src/routes'
/** Every address of rust/routes.toml: its route under src/app, and the Rust file that answers instead. */
const PORTED: Record<string, { route: string; rust: string; only?: string[] }> = {
  '/.well-known/openai-apps-challenge': { route: 'api/well-known/openai-apps-challenge', rust: 'rust/crates/eno-server/src/documents.rs' },
  '/api/geo': { route: 'api/geo', rust: `${GEO}/units.rs` },
  '/api/geo/boundaries': { route: 'api/geo/boundaries', rust: `${GEO}/boundaries.rs` },
  '/api/geo/ward-areas': { route: 'api/geo/ward-areas', rust: `${GEO}/ward_areas.rs` },
  '/api/geo/boundary': { route: 'api/geo/boundary', rust: `${GEO}/boundary.rs` },
  '/api/fx': { route: 'api/fx', rust: `${GEO}/fx.rs` },
  '/api/translate': { route: 'api/translate', rust: 'rust/crates/eno-ai/src/routes/translate.rs' },
  '/api/geocode/suggest': { route: 'api/geocode/suggest', rust: `${GEO}/suggest.rs` },
  '/api/geocode/search': { route: 'api/geocode/search', rust: `${GEO}/search.rs` },
  '/api/reverse-geocode': { route: 'api/reverse-geocode', rust: `${GEO}/reverse.rs` },
  // Documents. What they say is in a file of rust/contract, which --check compares with the code, so `only` names the files
  // that decide headers and logic; what those import is not counted.
  '/robots.txt': { route: 'robots.txt', rust: `${PAGES}/robots_txt.rs`, only: [] },
  '/ads.txt': { route: 'ads.txt', rust: `${PAGES}/ads_txt.rs`, only: [] },
  '/app-ads.txt': { route: 'app-ads.txt', rust: `${PAGES}/app_ads_txt.rs`, only: [] },
  '/openapi.json': { route: 'openapi.json', rust: `${PAGES}/openapi_json.rs`, only: [] },
  '/api/v1/openapi.json': { route: 'api/v1/openapi.json', rust: 'rust/crates/eno-partner/src/routes/v1_openapi_json.rs', only: [] },
  '/schemamap.xml': { route: 'schemamap.xml', rust: `${PAGES}/schemamap_xml.rs`, only: [] },
  '/app': { route: 'app', rust: `${PAGES}/app.rs`, only: ['src/lib/app-store-links.ts', 'src/lib/i18n/langs.ts'] },
  '/auth.md': { route: 'md/auth', rust: `${AGENTS}/md_auth.rs`, only: [] },
  '/md/auth': { route: 'md/auth', rust: `${AGENTS}/md_auth.rs`, only: [] },
  '/pricing.md': { route: 'md/pricing', rust: `${AGENTS}/md_pricing.rs`, only: [] },
  '/md/pricing': { route: 'md/pricing', rust: `${AGENTS}/md_pricing.rs`, only: [] },
  '/api/native/promo-slides': { route: 'api/native/promo-slides', rust: 'rust/crates/eno-account/src/routes/native_promo_slides.rs', only: [] },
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

function filesOf(route: string, only?: string[]): Record<string, string> {
  const found = new Map<string, string>()
  const open = [join(ROOT, 'src/app', route, 'route.ts'), ...(only ?? []).map((file) => join(ROOT, file))]
  for (let file = open.pop(); file; file = open.pop()) {
    const name = relative(ROOT, file)
    if (found.has(name) || LEFT_OUT.some((r) => r.test(name))) continue
    const source = parse(file)
    found.set(name, fingerprint(source))
    if (!only && !NOT_FOLLOWED.has(name)) open.push(...imported(source))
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
  return Object.fromEntries(paths.filter((p) => PORTED[p]).map((p) => [p, { rust: PORTED[p].rust, files: filesOf(PORTED[p].route, PORTED[p].only) }]))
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
