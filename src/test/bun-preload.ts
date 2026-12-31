// `bun test`'s preload (bunfig.toml [test] preload): what vitest.config.ts sets for vitest, the same for Bun's own runner.
// - `server-only` → an empty module (the package throws outside a React Server Component; tests run plain server logic).
// - bare `undici` → the REAL package: under Bun a bare 'undici' is Bun's built-in stand-in (a no-op Agent), while the built
//   server loads the real one (vitest.config.ts has the same alias and the why). ⛔ By mock.module, not the plugin's onResolve:
//   Bun answers a built-in name before any plugin is asked (measured 2026-12-21: with onResolve the Agent was still Bun's).
//   A test's own vi.mock('undici') still replaces it (llm-openai.test.ts does).
// - jsdom stays on 31.2 (package.json `~31.2.0`): Bun 1.5.0's own jsdom environment reads jsdom's generated/idl/utils.js, which
//   31.3.0 no longer has, so URL.createObjectURL of a File throws "undefined is not an object (evaluating 'getBlobImpl')"
//   (measured 2026-12-31: 24 photo tests). Try again with the next Bun.
// - the two test-only env values vitest's `test.env` sets. `@/` needs nothing here: Bun reads tsconfig.json's paths.
import { createRequire } from 'node:module'
import { fileURLToPath } from 'node:url'

// Bun's own APIs, typed here rather than through @types/bun (which would put Bun's globals into every app file's types).
type OnResolve = (o: { filter: RegExp }, f: () => { path: string }) => void
const { plugin } = (globalThis as unknown as { Bun: { plugin: (p: { name: string; setup: (b: { onResolve: OnResolve }) => void }) => void } }).Bun
const bunTest = 'bun:test'
const { mock, beforeAll } = (await import(bunTest)) as {
  mock: { module: (name: string, factory: () => unknown) => void }
  beforeAll: (fn: () => Promise<void> | void) => void
}

process.env.SUPABASE_SECRET_KEY = 'test-only-signing-secret-do-not-use-in-prod'
process.env.NEXT_PUBLIC_ENO_EDITION = 'services'

const emptyModule = fileURLToPath(new URL('./empty-module.ts', import.meta.url))
const realUndici = fileURLToPath(new URL('../../node_modules/undici/index.js', import.meta.url))

plugin({
  name: 'eno-test-aliases',
  setup(build) {
    build.onResolve({ filter: /^server-only$/ }, () => ({ path: emptyModule }))
  },
})
mock.module('undici', () => createRequire(import.meta.url)(realUndici))

// ⛔ A jsdom file starts while its document is still 'interactive' under bun test (measured 2026-12-21: 'complete' ~ms later),
// where vitest's environment hands over a loaded one. Code that waits for the load event (the splash reveal, the lane gate, the
// engagement grace) then ran its tests against a page that had not loaded, and under a busy parallel run they failed. Every
// jsdom file now starts on a loaded document, as under vitest; at most 2 s (then a warning), so a load that never comes cannot
// hang the run.
beforeAll(async () => {
  if (typeof document === 'undefined' || document.readyState === 'complete') return
  await new Promise<void>((done) => {
    const t = setTimeout(() => {
      console.warn(`bun-preload: the test document did not load within 2 s (readyState ${document.readyState}); running anyway`)
      done()
    }, 2_000)
    window.addEventListener('load', () => { clearTimeout(t); done() }, { once: true })
  })
})
