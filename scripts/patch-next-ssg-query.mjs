#!/usr/bin/env node
/**
 * ⛔ A CACHED PAGE MUST NOT CARRY THE QUERY OF THE VISITOR WHO MADE IT (owner "yes fix", 2026-12-21).
 *
 * Next renders a page it will cache (ISR: `ssgCacheKey` set in its page runtime) with the REQUEST'S URL and query, and the
 * RSC payload carries them: row 0's `c` (the URL, split on `/`) and `q` (`?q=…`). The cache entry is keyed by the path
 * alone, so every later visitor got the first visitor's query in the page source. Measured on the live site 2026-12-21:
 * `/c/property?q=zqlivecheck2` answered with a page holding `zqlivecheck1`, a search typed by someone else; the same on Node
 * and on Bun, so not a runtime matter. (Only the payload: the page's text does not use the query, and the browser's own
 * router state takes the address bar's URL.)
 *
 * The patch: a render whose result is cached gets the request URL without its query, and an empty query. A page Next
 * caches cannot read searchParams (that makes it dynamic, and a dynamic render is never cached), so nothing on the page
 * changes but those two fields, which then match what `next build` prerenders. A dynamic render keeps both.
 *
 * Runs at the start of `npm run build` (before `next build`, which compiles this template into .next/server), beside
 * scripts/patch-next-image-optimizer.mjs. An unknown shape fails the build: a silent no-op leaks searches again. CI and the
 * Dockerfile's BUILDER stage (after `npm run build`) run `--check-built .next` on the compiled server.
 */
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { createRequire } from 'node:module'
import { fileURLToPath } from 'node:url'

/** Written into the patched files. Bump the suffix if AFTER changes. */
export const MARK = 'eno-patch: cached render without the query v1'

/** The render context as Next 16.5 writes it, in both its CommonJS and ESM copies. */
const BEFORE = /(\n([ \t]+)const context = \{\n[ \t]+)requestUrl: req\.url,(\n[ \t]+requestHeaders: req\.headers,\n[ \t]+)query,\n/

/** 'patched' | 'unpatched' | 'unknown' */
export function classify(source) {
  if (source.includes(MARK)) return 'patched'
  return BEFORE.test(source) ? 'unpatched' : 'unknown'
}

/** Pure: the source with the patch, or throws when the file is not a shape this knows. */
export function patchRuntime(source) {
  const state = classify(source)
  if (state === 'unknown') {
    throw new Error("next/dist/(esm/)build/templates/app-page-runtime.js: the render context has a shape this patch does not know. Read doRender's `context` and `ssgCacheKey` again before changing it: a silent no-op puts visitors' searches into cached pages.")
  }
  if (state === 'patched') return source
  const out = source.replace(BEFORE, (_m, head, indent, mid) =>
    `\n${indent}// ${MARK} (scripts/patch-next-ssg-query.mjs)${head}requestUrl: ssgCacheKey !== null ? req.url.split('?')[0] : req.url,${mid}query: ssgCacheKey !== null ? {} : query,\n`)
  if (classify(out) !== 'patched' || !out.includes("requestUrl: ssgCacheKey !== null ? req.url.split('?')[0] : req.url,")) throw new Error('patch applied but the result does not read as patched')
  return out
}

/**
 * The compiled render context after the patch (minified or not, names are the minifier's), and ANY `requestUrl` that is still the
 * bare request URL, whatever the layout or field order: one of those anywhere means a render context the patch missed.
 */
const BUILT_PATCHED = /requestUrl\s*:[^,{}]{1,80}\.url\.split\(\s*(["'])\?\1\s*\)\[0\]\s*:\s*[A-Za-z_$][\w$]*\.url\s*,/g
const BUILT_UNPATCHED = /requestUrl\s*:\s*[A-Za-z_$][\w$]*\.url\s*[,}]/g

/**
 * Counts the patched and unpatched render contexts in the compiled server under `dir` (a `.next`): its `server`, and the copy
 * `next build` puts in `standalone/.next/server` (what the image runs) when there is one.
 */
export function scanBuilt(dir) {
  let patched = 0, unpatched = 0
  const walk = (d) => {
    for (const e of readdirSync(d, { withFileTypes: true })) {
      const f = join(d, e.name)
      if (e.isDirectory()) walk(f)
      else if (/\.[cm]?js$/.test(e.name)) {
        const t = readFileSync(f, 'utf8')
        patched += (t.match(BUILT_PATCHED) ?? []).length
        unpatched += (t.match(BUILT_UNPATCHED) ?? []).length
      }
    }
  }
  walk(join(dir, 'server'))
  if (existsSync(join(dir, 'standalone', '.next', 'server'))) walk(join(dir, 'standalone', '.next', 'server'))
  return { patched, unpatched }
}

// CLI: patch both installed copies in place. `--check` only reports, and fails unless both are patched.
// `--check-built <.next dir>`: the compiled server must hold the patched render context and no unpatched one (CI, Dockerfile).
if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const require = createRequire(import.meta.url)
  const check = process.argv.includes('--check')
  const built = process.argv.indexOf('--check-built')
  try {
    if (built > -1) {
      const dir = process.argv[built + 1]
      if (!dir) throw new Error('--check-built needs the .next directory')
      const { patched, unpatched } = scanBuilt(dir)
      console.log(`${dir}: ${patched} patched render context(s), ${unpatched} unpatched`)
      if (unpatched > 0) console.error('✗ a `requestUrl: <x>.url` is still in the compiled server: Next added or moved a render context this patch does not reach, or app code writes that exact key (rename it)')
      process.exit(patched > 0 && unpatched === 0 ? 0 : 1)
    }
    const { version } = require(require.resolve('next/package.json', { paths: [process.cwd()] }))
    const files = ['next/dist/build/templates/app-page-runtime.js', 'next/dist/esm/build/templates/app-page-runtime.js']
      .map((f) => require.resolve(f, { paths: [process.cwd()] }))
    // Both read and patched in memory before either is written: an unknown shape leaves both untouched.
    const plan = files.map((file) => { const src = readFileSync(file, 'utf8'); return { file, src, state: classify(src) } })
    if (check) {
      for (const p of plan) console.log(`next ${version}: ${p.file.split('node_modules/')[1]} ${p.state}`)
      process.exit(plan.every((p) => p.state === 'patched') ? 0 : 1)
    }
    const out = plan.map((p) => ({ ...p, out: patchRuntime(p.src) }))
    for (const p of out) if (p.out !== p.src) writeFileSync(p.file, p.out)
    console.log(`next ${version}: app-page-runtime ${out.every((p) => p.out === p.src) ? 'already patched' : 'patched'} (cached render without the query)`)
  } catch (e) {
    console.error(`✗ ${e.message}`)
    process.exit(1)
  }
}
