// Loads the real route() wrapper without a database or a session: only the caller lookup and the limiter are replaced, and what
// they answer is set per case. Import this before any application module.
import { AsyncLocalStorage } from 'node:async_hooks'
import { readFileSync } from 'node:fs'
import { ROOT } from './env'

// Next's server puts it on globalThis before its own modules load; they throw without it.
;(globalThis as { AsyncLocalStorage?: unknown }).AsyncLocalStorage = AsyncLocalStorage

type Loader = { contents: string; loader: 'ts' }
type Build = {
  onResolve: (o: { filter: RegExp }, f: () => { path: string }) => void
  onLoad: (o: { filter: RegExp }, f: () => Loader) => void
}
const { plugin } = (globalThis as unknown as { Bun: { plugin: (p: { name: string; setup: (b: Build) => void }) => void } }).Bun

/** `query` and `execute` stand in for the two raw calls of `db`; without them a route finds its database away. */
export type StubState = { profileId: string | null; admin: string | null; limited: boolean; resetSec: number; query?: (sql: { values: unknown[] }) => Promise<unknown[]>; execute?: (sql: { values: unknown[] }) => Promise<number> }
export const state: StubState = { profileId: null, admin: null, limited: false, resetSec: 42 }
;(globalThis as { __contractStub?: StubState }).__contractStub = state

const S = '(globalThis as any).__contractStub'
const SOURCES: Record<string, string> = {
  'lib/db.ts': `export const db = { get $queryRaw() { return ${S}.query }, get $executeRaw() { return ${S}.execute } } as any`,
  'lib/admin.ts': `
    export const getAdmin = async () => ${S}.admin
    export const getCurrentProfileId = async () => ${S}.profileId
    export const getCurrentProfile = async () => (${S}.profileId ? { id: ${S}.profileId } : null)`,
  'lib/ratelimit.ts': `
    export const rateLimit = async (_n: string, _k: string, limit: number) =>
      ({ success: !${S}.limited, remaining: 0, limit, resetSec: ${S}.resetSec, windowSec: 60 })
    export const kv = new Proxy({}, { get: (_t, name) => { throw new Error('the export must not use kv.' + String(name)) } }) as any`,
  'lib/log.ts': 'export const logError = () => {}; export const logWarn = () => {}',
}

/**
 * Constants a module keeps to itself, read by adding one export to it as it loads. A renamed or removed name is a load error,
 * never an empty list.
 */
const PRIVATE: Record<string, string[]> = {
  'proxy.ts': ['APP_ORIGINS', 'MUTATING', 'LOOPBACK', 'APEX_FILE'],
  'lib/storefront-host.ts': ['INFRA_SUBDOMAINS'],
  'lib/handle-format.ts': ['RESERVED'],
  'lib/ios-hide-visa-api.ts': ['ALLOWED_METHODS'],
  'lib/client-ip.ts': ['OFF_EDGE_BUCKET'],
  'app/app/route.ts': ['COPY'],
  'lib/geo-suggest.ts': ['VN'],
  'app/api/geo/route.ts': ['CACHE'],
  'app/api/geo/boundary/route.ts': ['MISS_TTL_DAYS'],
  'app/api/geo/ward-areas/route.ts': ['MAX_PAIRS'],
  'lib/ward-areas.ts': ['areaMemo'],
  'app/api/geocode/search/route.ts': ['VN', 'CACHE_MS', 'CACHE_MAX'],
  'app/api/geocode/suggest/route.ts': ['TIMEOUT_MS', 'DOWN_MS', 'CACHE_MS', 'CACHE_MAX'],
  'app/api/reverse-geocode/route.ts': ['DISTRICT_KEYS', 'GEOCODE_CACHE_TTL_MS', 'GEOCODE_CACHE_MAX'],
  'lib/i18n/place-names.ts': ['TONE_SWAPS', 'SAFE_SINGLE_EN', 'SAME_PLACE', 'ANY_CASE', 'FOLD_SAFE', 'RUN_TOGETHER_EN', 'NO_EN_TO_VI', 'AMBIGUOUS', 'AMBIGUOUS_UNMARKED', 'LOCATIVES', 'HONORIFICS', 'EN_PLACE_WORDS', 'ONE_READING_VI'],
}
export type WithPrivate = { __contract: Record<string, unknown> }

plugin({
  name: 'contract-stubs',
  setup(build) {
    build.onResolve({ filter: /^server-only$/ }, () => ({ path: `${ROOT}/src/test/empty-module.ts` }))
    for (const [file, contents] of Object.entries(SOURCES)) {
      const filter = new RegExp(`/src/${file.replace(/[.]/g, '\\.')}$`)
      build.onLoad({ filter }, () => ({ contents, loader: 'ts' }))
    }
    // next.config builds patterns from a folder listing, whose order is the file system's: sorted, the JSON is the same everywhere.
    build.onLoad({ filter: /\/src\/lib\/root-segments\.ts$/ }, () => {
      const source = readFileSync(`${ROOT}/src/lib/root-segments.ts`, 'utf8')
      const sorted = source.replaceAll('readdirSync(base, { withFileTypes: true })', '$&.sort((a, b) => (a.name < b.name ? -1 : 1))')
      if (sorted.split('.sort((a, b) =>').length - 1 !== source.split('readdirSync(').length - 1) throw new Error('src/lib/root-segments.ts reads a folder in a way this export does not sort')
      return { contents: sorted, loader: 'ts' }
    })
    for (const [file, names] of Object.entries(PRIVATE)) {
      const path = `${ROOT}/src/${file}`
      build.onLoad({ filter: new RegExp(`/src/${file.replace(/[.]/g, '\\.')}$`) }, () => ({
        contents: `${readFileSync(path, 'utf8')}\nexport const __contract = { ${names.join(', ')} }\n`,
        loader: 'ts',
      }))
    }
  },
})
