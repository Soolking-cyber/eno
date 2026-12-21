import { describe, expect, it } from 'vitest'
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MARK, classify, patchRuntime, scanBuilt } from '../../scripts/patch-next-ssg-query.mjs'

/**
 * scripts/patch-next-ssg-query.mjs (2026-12-21): a page Next caches is rendered without the visitor's query, so no later
 * visitor gets someone else's search in the page's RSC payload. e2e/ci/cached-query.spec.ts holds the built server to it.
 */
const require = createRequire(import.meta.url)
const RUNTIMES = ['next/dist/build/templates/app-page-runtime.js', 'next/dist/esm/build/templates/app-page-runtime.js']

describe('the installed Next', () => {
  for (const f of RUNTIMES) {
    it(`${f}: patches (or already is), and the result renders a cached page without the query`, () => {
      const src = readFileSync(require.resolve(f), 'utf8')
      expect(['patched', 'unpatched']).toContain(classify(src)) // never 'unknown': the build would fail on it
      const out = patchRuntime(src)
      expect(classify(out)).toBe('patched')
      expect(out).toContain(MARK)
      expect(out).toContain("requestUrl: ssgCacheKey !== null ? req.url.split('?')[0] : req.url,")
      expect(out).toContain('query: ssgCacheKey !== null ? {} : query,')
      expect(patchRuntime(out)).toBe(out) // twice is once
      // ssgCacheKey is declared in the same function as the render context, before it.
      const ctx = out.indexOf('const context = {')
      const decl = out.lastIndexOf('let ssgCacheKey = null;', ctx)
      expect(decl).toBeGreaterThan(-1)
      expect(out.slice(decl, ctx)).not.toMatch(/\n {4}async function /)
    })
  }
})

describe('a shape it does not know', () => {
  it('fails rather than leaving the leak in place', () => {
    expect(() => patchRuntime('const context = { requestUrl: req.originalUrl, query }')).toThrow(/does not know/)
  })
})

describe('the compiled server (--check-built)', () => {
  const tree = (body: string) => {
    const d = mkdtempSync(join(tmpdir(), 'ssgq-'))
    mkdirSync(join(d, 'server/chunks/ssr'), { recursive: true })
    writeFileSync(join(d, 'server/chunks/ssr/x.js'), body)
    return d
  }
  it('reads the live image\'s minified shape (2026-12-21) as unpatched', () => {
    expect(scanBuilt(tree('x=f(r),y={requestUrl:r.url,requestHeaders:r.headers,query:ai,params:aj,page:Z}'))).toEqual({ patched: 0, unpatched: 1 })
  })
  it('counts an unpatched context in any layout or field order, and the standalone copy', () => {
    expect(scanBuilt(tree('const context = {\n  requestHeaders: req.headers,\n  requestUrl: req.url,\n  query,\n}'))).toEqual({ patched: 0, unpatched: 1 })
    const d = tree('y={requestUrl:null!==aX?r.url.split("?")[0]:r.url,requestHeaders:r.headers,query:null!==aX?{}:ai,params:aj}')
    mkdirSync(join(d, 'standalone/.next/server/chunks'), { recursive: true })
    writeFileSync(join(d, 'standalone/.next/server/chunks/y.js'), 'y={requestUrl:r.url,requestHeaders:r.headers,query:ai}')
    expect(scanBuilt(d)).toEqual({ patched: 1, unpatched: 1 })
  })
  it('reads the patched shape, either quote, as patched', () => {
    expect(scanBuilt(tree('y={requestUrl:null!==aX?r.url.split("?")[0]:r.url,requestHeaders:r.headers,query:null!==aX?{}:ai,params:aj}'))).toEqual({ patched: 1, unpatched: 0 })
    expect(scanBuilt(tree("y={requestUrl:null!==aX?r.url.split('?')[0]:r.url,requestHeaders:r.headers,query:null!==aX?{}:ai,params:aj}"))).toEqual({ patched: 1, unpatched: 0 })
  })
})
